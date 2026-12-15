//! The pill at the window's foot (glut-gui G10): what the terminal writes under its input — the mode, the model, the
//! context used, the session's cost and the branch —, each a word of its own the owner may click.

use glut_app::text::tokens;

/// What the pill shows, worked out from the session; the window draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pill {
    pub mode: String,
    pub model: String,
    /// "12.4k / 200.0k", or the tokens alone where the model's window is unknown; `None` before the first answer.
    pub context: Option<String>,
    /// "$0.12"; `None` on a plan (its use has no price) or where no price is known.
    pub cost: Option<String>,
    pub branch: Option<String>,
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

/// A session's cost in dollars, as the pill shows it: in the language's own way, as the terminal's footer does.
pub fn cost(dollars: f64) -> String {
    glut::lang::usd(dollars, 2)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_cost_reads_in_cents() {
        assert_eq!(cost(0.1234), "$0.12");
    }
}
