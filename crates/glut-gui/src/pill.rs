//! The pill at the window's foot (glut-gui G10): what the terminal writes under its input — the mode, the model, the
//! context used, the session's cost and the branch —, each a word of its own the owner may click.

use glut::permissions::Mode;
use glut_app::text::tokens;

/// What the pill shows, worked out from the session; the window draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pill {
    pub mode: Mode,
    /// The model by its own name, without the provider's prefix (`deepseek/…`).
    pub model: String,
    /// "12.4k / 200.0k", or the tokens alone where the model's window is unknown; `None` before the first answer.
    pub context: Option<String>,
    /// How much of the model's window is used, 0 to 1, where the window is known.
    pub share: Option<f32>,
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

/// How much of the window is used, 0 to 1; `None` before the first answer or where the window is unknown.
pub fn share(used: u64, window: Option<u32>) -> Option<f32> {
    let window = window.filter(|window| *window > 0)?;
    (used > 0).then(|| (used as f32 / window as f32).min(1.0))
}

/// A model's name as the pill shows it: a router's id without its maker (`deepseek/deepseek-v4` → `deepseek-v4`).
pub fn model_shown(name: &str) -> &str {
    name.rsplit_once('/').map_or(name, |(_, own)| own)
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
    fn a_cost_reads_in_cents() {
        assert_eq!(cost(0.1234), "$0.12");
    }
}
