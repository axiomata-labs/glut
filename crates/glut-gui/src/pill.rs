//! The pill at the window's foot (glut-gui G10): what the terminal writes under its input for a session — the mode,
//! the Keychain left open, the provider, model and effort, the context with the cache's warmth, the model's speed, the
//! cost (a plan's name on a subscription) and the branch —, each a part of its own.

use glut::permissions::Mode;
use glut_app::meter::Near;
use glut_app::text::tokens;

use crate::panel::State;

/// What the pill shows, worked out from the session; the window draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pill {
    pub mode: Mode,
    /// The Keychain open to every command (T74): shown as a warning as long as it is.
    pub keychain_open: bool,
    pub provider: String,
    /// The model by its own name, without the provider's prefix (`deepseek/…`).
    pub model: String,
    pub effort: Option<String>,
    /// "12.4k / 200.0k", or the tokens alone where the model's window is unknown; `None` before the first answer.
    pub context: Option<String>,
    /// How much of the model's window is used, 0 to 1, where the window is known.
    pub share: Option<f32>,
    /// How near the context is to where the run compacts: what colour it wears.
    pub near: Near,
    /// The role the session plays.
    pub role: Option<String>,
    /// Whether the provider's cache still holds the prompt; `None` until it said it caches at all.
    pub warm: Option<bool>,
    /// "52 tok/s": how fast the model wrote at the last turn; `None` while one works.
    pub rate: Option<String>,
    pub spend: Option<Spend>,
    pub branch: Option<String>,
    /// The owner's editor the session is connected to.
    pub editor: Option<String>,
    /// The sessions behind the window that work, wait or are done.
    pub behind: Option<Rest>,
    /// Which of the vi modes the message's field is in, where the owner writes with them (`/vim`).
    pub vim: Option<glut_app::vi::Mode>,
}

/// Of the sessions behind the window: how many there are, how the one stands that wants the owner most, and a line on
/// each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rest {
    pub state: State,
    pub count: usize,
    pub lines: Vec<String>,
}

/// The page's widths, px, from which the pill says everything, and from which it still says the cost and the branch.
const FULL_FROM: f32 = 780.;
const SHORT_FROM: f32 = 560.;
/// And from which it says how full the context is while that is no trouble.
const LEAST_FROM: f32 = 330.;

/// How much the pill says on a page of some width: a narrow one shortens it instead of letting it reach under its
/// neighbours (as Lohe's does).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fit {
    /// Everything.
    #[default]
    Full,
    /// Without the provider, the effort, the context's meter and the speed.
    Short,
    /// The mode, the Keychain left open, the model and the context.
    Least,
    /// The mode, the Keychain left open and the model; the context once it runs full.
    Bare,
}

impl Fit {
    pub fn of(width: f32) -> Self {
        if width >= FULL_FROM {
            Self::Full
        } else if width >= SHORT_FROM {
            Self::Short
        } else if width >= LEAST_FROM {
            Self::Least
        } else {
            Self::Bare
        }
    }
}

/// What the session's use comes to: money, or a subscription's name where its use has no price (PV4).
#[derive(Debug, Clone, PartialEq)]
pub enum Spend {
    Cost(String),
    Plan(String),
    /// What is spent of the session's own limit (`/budget`).
    Limit(String),
}

impl Spend {
    /// What the pill says of a session that cost `dollars` so far, on the subscription `plan`, with `limit` spent of
    /// what it may (`$0.84 / $2`, `120k / 1M`), which counts `money` or tokens.
    pub fn of(
        dollars: Option<f64>,
        plan: Option<String>,
        limit: Option<String>,
        money: bool,
    ) -> Option<Self> {
        let spend = match (dollars, plan) {
            (Some(dollars), _) => Some(Self::Cost(cost(dollars))),
            (None, plan) => plan.map(Self::Plan),
        };
        match (limit, spend) {
            (None, spend) => spend,
            // Tokens alone would read like the context beside them.
            (Some(limit), Some(Self::Cost(what) | Self::Plan(what))) if !money => {
                Some(Self::Limit(format!("{what} · {limit}")))
            }
            (Some(limit), _) => Some(Self::Limit(limit)),
        }
    }
}

/// The context used of the model's window, as the pill shows it.
pub fn context(used: u64, window: Option<u32>) -> Option<String> {
    if used == 0 {
        return None;
    }
    let used = tokens(used);
    Some(match window {
        Some(window) => format!("{used} / {}", tokens(u64::from(window))),
        None => used,
    })
}

/// How much of the window is used, 0 to 1; `None` before the first answer or where the window is unknown.
pub fn share(used: u64, window: Option<u32>) -> Option<f32> {
    let window = window.filter(|window| *window > 0)?;
    (used > 0).then(|| (used as f32 / window as f32).min(1.0))
}

/// A model's name as the pill shows it: a router's id without its maker (`deepseek/deepseek-v4` → `deepseek-v4`).
pub fn model_shown(name: &str) -> &str {
    name.rsplit_once('/').map_or(name, |(_, own)| own)
}

/// A session's cost in dollars, as the pill shows it: in the language's own way, to the hundredth of a cent, as the
/// terminal's footer does (a cheap model's turn costs less than a cent).
pub fn cost(dollars: f64) -> String {
    glut::lang::usd(dollars, 4)
}

/// The model's speed as the pill shows it.
pub fn rate(tokens_per_second: f64) -> String {
    format!("{tokens_per_second:.0} tok/s")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_page_shortens_the_pill() {
        assert_eq!(Fit::of(1020.), Fit::Full);
        assert_eq!(Fit::of(640.), Fit::Short);
        assert_eq!(Fit::of(420.), Fit::Least);
        assert_eq!(Fit::of(240.), Fit::Bare);
    }

    #[test]
    fn a_limit_stands_beside_what_it_counts() {
        let of = |dollars, plan: Option<&str>, limit: Option<&str>, money| {
            Spend::of(
                dollars,
                plan.map(str::to_owned),
                limit.map(str::to_owned),
                money,
            )
        };
        let limit = |shown: &str| Some(Spend::Limit(shown.into()));
        assert_eq!(of(None, None, None, false), None);
        assert_eq!(
            of(None, Some("Plus"), None, false),
            Some(Spend::Plan("Plus".into()))
        );
        assert_eq!(
            of(Some(0.84), None, Some("$0.84 / $2"), true),
            limit("$0.84 / $2")
        );
        assert_eq!(
            of(None, Some("Plus"), Some("120k / 1M"), false),
            limit("Plus · 120k / 1M")
        );
        assert_eq!(of(None, None, Some("0 / 1M"), false), limit("0 / 1M"));
    }

    #[test]
    fn the_context_reads_short_and_waits_for_the_first_answer() {
        assert_eq!(context(0, Some(200_000)), None);
        assert_eq!(
            context(12_400, Some(200_000)).as_deref(),
            Some("12.4k / 200.0k")
        );
        assert_eq!(context(900, None).as_deref(), Some("900"));
    }

    #[test]
    fn the_share_waits_for_a_window_and_never_passes_it() {
        assert_eq!(share(0, Some(100)), None);
        assert_eq!(share(50, None), None);
        assert_eq!(share(50, Some(100)), Some(0.5));
        assert_eq!(share(500, Some(100)), Some(1.0));
    }

    #[test]
    fn a_model_shows_without_its_maker() {
        assert_eq!(
            model_shown("deepseek/deepseek-v4.1-flash"),
            "deepseek-v4.1-flash"
        );
        assert_eq!(model_shown("gpt-5"), "gpt-5");
    }

    #[test]
    fn a_cost_reads_to_the_hundredth_of_a_cent_and_a_rate_whole() {
        assert_eq!(cost(0.012_34), "$0.0123");
        assert_eq!(rate(52.4), "52 tok/s");
    }
}
