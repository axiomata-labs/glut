//! The meter, exact (T16): what the session spent and where — per turn of the owner's, per tool, and what Glut lean
//! spared, and how fast the model writes. Counted here for every surface; the TUI's Meter tab and footer and the
//! window's pill draw from the same sums.

use std::collections::HashMap;

use glut::Event;
use glut::config::Prices;
use glut::model::Usage;

pub use crate::text::tokens;

/// One turn of the owner's: one run, its subagents included.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Turn {
    /// Counted from 1 in the session.
    pub number: usize,
    pub usage: Usage,
    pub cost: Option<f64>,
    /// The model's calls, a subagent's included.
    pub calls: u32,
    /// Tool calls.
    pub tools: u32,
    /// The tokens the session's own calls wrote while their answers streamed, and how long that took (TUI10): the
    /// speed the model writes at.
    pub written: u64,
    pub writing: std::time::Duration,
    /// How long the turn's first call took to its first piece of answer.
    pub first_token: Option<std::time::Duration>,
}

impl Turn {
    /// Tokens a second the model wrote at this turn; `None` where nothing streamed.
    pub fn rate(&self) -> Option<f64> {
        let seconds = self.writing.as_secs_f64();
        (self.written > 0 && seconds > 0.05).then(|| self.written as f64 / seconds)
    }
}

/// How often one tool was called and failed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolCount {
    pub calls: u32,
    pub failed: u32,
}

/// What the session spent, by turn and by tool.
#[derive(Debug, Default)]
pub struct Meter {
    /// Every turn of the session, oldest first.
    pub turns: Vec<Turn>,
    pub tools: HashMap<String, ToolCount>,
    /// What Glut lean spared this session: calls and characters before and after.
    pub lean: (usize, usize, usize),
    /// What Glut lean spared on every run so far (`glut gain`): calls and characters spared, read when the tab opens.
    pub lean_all: Option<(usize, usize)>,
    /// The prices of each subagent on a model of its own (T37a), by its `task` call: its `Started` says them.
    sub_prices: HashMap<String, Prices>,
    /// When the session's own call under way was sent — the turn's start, or the last tool's answer before it.
    call_sent: Option<std::time::Instant>,
    /// When the call under way sent its first piece, and how many characters it has sent since (TUI10).
    streaming: Option<(std::time::Instant, usize)>,
}

/// Characters a token of English or code holds, roughly: what the speed is guessed by while an answer streams, before
/// the provider counts its tokens.
const CHARS_PER_TOKEN: f64 = 4.0;

impl Meter {
    /// Tokens a second the answer streaming now comes at, guessed from its characters; `None` when none streams, or
    /// too briefly to say.
    pub fn live_rate(&self) -> Option<f64> {
        let (since, chars) = self.streaming?;
        let seconds = since.elapsed().as_secs_f64();
        (seconds > 0.3 && chars > 0).then(|| chars as f64 / CHARS_PER_TOKEN / seconds)
    }

    /// The speed of the last turn that streamed.
    pub fn last_rate(&self) -> Option<f64> {
        self.turns.iter().rev().find_map(Turn::rate)
    }
}

/// What the Meter tab says beside the sums: the window and how the turn under way stands.
pub struct Window {
    /// The prompt's tokens at the last model call.
    pub used: u64,
    /// The window, and where it comes from.
    pub window: Option<(u32, &'static str)>,
    /// From where the run compacts itself; `None` when it does not (switched off, no window).
    pub compacts_at: Option<u64>,
    pub effort: Option<String>,
    pub budget: Option<String>,
    /// The session's sums as the header shows them — a `/compact` and a handoff included, which are no turn.
    pub usage: Usage,
    pub cost: Option<f64>,
    /// What the meter says where a subscription's use stands instead of money (PV4).
    pub plan: Option<String>,
}

impl Meter {
    /// Takes in one event of the session's runs, its cost at `prices`.
    pub fn take(&mut self, event: &Event, prices: Option<Prices>) {
        self.take_at(event, prices, 0);
    }

    fn take_at(&mut self, event: &Event, prices: Option<Prices>, depth: u32) {
        // The next call goes once the tools have answered: its wait is counted from the last of them (TUI10).
        if depth == 0 && matches!(event, Event::ToolResult { .. }) {
            self.call_sent = Some(std::time::Instant::now());
        }
        match event {
            Event::Started { .. } if depth == 0 => {
                let number = self.turns.len() + 1;
                self.turns.push(Turn {
                    number,
                    ..Turn::default()
                });
                self.call_sent = Some(std::time::Instant::now());
                self.streaming = None;
            }
            // The session's own answer streaming (TUI10): when it began, and how much came.
            Event::TextDelta { text, .. } | Event::ReasoningDelta { text, .. } if depth == 0 => {
                let now = std::time::Instant::now();
                match &mut self.streaming {
                    Some((_, chars)) => *chars += text.chars().count(),
                    None => {
                        self.streaming = Some((now, text.chars().count()));
                        let waited = self.call_sent.map(|sent| now.duration_since(sent));
                        let turn = self.turn();
                        if turn.first_token.is_none() {
                            turn.first_token = waited;
                        }
                    }
                }
            }
            Event::Sub { depth, task, event } => {
                // Each start says it anew: a provider that numbers its calls the same in every reply reuses a task id.
                if let (Some(task), Event::Started { prices, .. }) = (task, &**event) {
                    match prices {
                        Some(own) => self.sub_prices.insert(task.clone(), *own),
                        None => self.sub_prices.remove(task),
                    };
                }
                let prices = task
                    .as_ref()
                    .and_then(|task| self.sub_prices.get(task).copied())
                    .or(prices);
                self.take_at(event, prices, *depth);
            }
            Event::Usage {
                input_tokens,
                cached_input_tokens,
                output_tokens,
                ..
            } => {
                let call = Usage {
                    input_tokens: *input_tokens,
                    cached_input_tokens: *cached_input_tokens,
                    output_tokens: *output_tokens,
                };
                // The session's own call ends: what it wrote, and how long its answer streamed.
                let streamed = if depth == 0 {
                    self.call_sent = Some(std::time::Instant::now());
                    self.streaming.take().map(|(since, _)| since.elapsed())
                } else {
                    None
                };
                let turn = self.turn();
                if let Some(took) = streamed {
                    turn.written += *output_tokens;
                    turn.writing += took;
                }
                turn.usage += call;
                turn.calls += 1;
                if let Some(prices) = prices {
                    *turn.cost.get_or_insert(0.0) += prices.cost_usd(&call);
                }
            }
            Event::ToolCall { name, .. } => {
                self.turn().tools += 1;
                self.tools.entry(name.clone()).or_default().calls += 1;
            }
            Event::ToolResult {
                name, ok: false, ..
            } => {
                self.tools.entry(name.clone()).or_default().failed += 1;
            }
            Event::Lean {
                chars_before,
                chars_after,
                ..
            } => {
                self.lean.0 += 1;
                self.lean.1 += chars_before;
                self.lean.2 += chars_after;
            }
            _ => {}
        }
    }

    /// The turn under way; a usage before any start (a compaction of its own) opens one.
    fn turn(&mut self) -> &mut Turn {
        if self.turns.is_empty() {
            self.turns.push(Turn {
                number: 1,
                ..Turn::default()
            });
        }
        let last = self.turns.len() - 1;
        &mut self.turns[last]
    }

    /// Reads what Glut lean spared on every run so far, from its count at `path`.
    pub fn read_lean_all(&mut self, path: &std::path::Path) {
        self.lean_all = glut::lean::totals(path, None).ok().map(|totals| {
            (
                totals.iter().map(|total| total.calls).sum(),
                totals.iter().map(glut::lean::Total::saved).sum(),
            )
        });
    }
}

/// The share of where the run compacts from which the context is heeded, and from which it is a fault.
pub const CONTEXT_HEED: f64 = 0.8;
pub const CONTEXT_FAULT: f64 = 0.95;

/// How near the context is to where the run compacts (to its window where it does not compact).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Near {
    Calm,
    Heed,
    Fault,
}

/// How near `used` tokens are to the run's limit: where it compacts, else the model's window.
pub fn near(used: u64, window: Option<u32>, compacts_at: Option<u64>) -> Near {
    let limit = compacts_at
        .or(window.map(u64::from))
        .filter(|limit| *limit > 0);
    let share = limit.map_or(0.0, |limit| used as f64 / limit as f64);
    if share >= CONTEXT_FAULT {
        Near::Fault
    } else if share >= CONTEXT_HEED {
        Near::Heed
    } else {
        Near::Calm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started() -> Event {
        Event::Started {
            model: "m".into(),
            cwd: ".".into(),
            tools: Vec::new(),
            prices: None,
        }
    }

    fn usage(input: u64, cached: u64, output: u64) -> Event {
        Event::Usage {
            turn: 1,
            input_tokens: input,
            cached_input_tokens: cached,
            output_tokens: output,
        }
    }

    #[test]
    fn the_context_is_heeded_by_where_the_run_compacts_else_by_its_window() {
        assert_eq!(near(100, Some(200), Some(160)), Near::Calm);
        assert_eq!(near(130, Some(200), Some(160)), Near::Heed);
        assert_eq!(near(155, Some(200), Some(160)), Near::Fault);
        assert_eq!(near(170, Some(200), None), Near::Heed);
        assert_eq!(near(170, None, None), Near::Calm);
    }

    #[test]
    fn the_speed_counts_the_streamed_answers_tokens_over_their_time_and_the_wait_for_the_first() {
        let mut meter = Meter::default();
        meter.take(
            &Event::Started {
                model: "m".into(),
                cwd: String::new(),
                tools: Vec::new(),
                prices: None,
            },
            None,
        );
        meter.take(
            &Event::TextDelta {
                turn: 1,
                text: "Hello world, this streams".into(),
            },
            None,
        );
        std::thread::sleep(std::time::Duration::from_millis(350));
        assert!(meter.live_rate().is_some(), "guessed while it streams");
        meter.take(
            &Event::Usage {
                turn: 1,
                input_tokens: 10,
                cached_input_tokens: 0,
                output_tokens: 70,
            },
            None,
        );
        assert!(meter.live_rate().is_none());
        let turn = &meter.turns[0];
        assert_eq!(turn.written, 70);
        assert!(turn.first_token.is_some());
        let rate = meter.last_rate().unwrap();
        assert!(rate > 50.0 && rate < 250.0, "{rate}");
    }

    #[test]
    fn a_subagent_on_a_model_of_its_own_is_priced_by_its_own() {
        let mine = Prices {
            input_per_m: 1.0,
            output_per_m: 1.0,
            cached_input_per_m: None,
        };
        let own = Prices {
            input_per_m: 10.0,
            ..mine
        };
        let sub = |event: Event| Event::Sub {
            depth: 1,
            task: Some("c1".into()),
            event: Box::new(event),
        };
        let mut meter = Meter::default();
        meter.take(&started(), Some(mine));
        meter.take(
            &sub(Event::Started {
                model: "big".into(),
                cwd: ".".into(),
                tools: Vec::new(),
                prices: Some(own),
            }),
            Some(mine),
        );
        meter.take(&sub(usage(1_000_000, 0, 0)), Some(mine));
        meter.take(&usage(1_000_000, 0, 0), Some(mine));
        let cost = meter.turns[0].cost.unwrap();
        assert!((cost - 11.0).abs() < 1e-9, "{cost}");
    }

    #[test]
    fn turns_tools_and_savings_are_summed_a_subagents_into_its_turn() {
        let prices = Prices {
            input_per_m: 1.0,
            output_per_m: 2.0,
            cached_input_per_m: None,
        };
        let mut meter = Meter::default();
        meter.take(&started(), Some(prices));
        meter.take(&usage(1_000_000, 500_000, 0), Some(prices));
        meter.take(&Event::tool_call(1, "c", "bash", "{}"), Some(prices));
        meter.take(
            &Event::tool_result(1, "c", "bash", false, "x"),
            Some(prices),
        );
        meter.take(
            &Event::Sub {
                depth: 1,
                task: None,
                event: Box::new(started()),
            },
            Some(prices),
        );
        meter.take(
            &Event::Sub {
                depth: 1,
                task: None,
                event: Box::new(usage(0, 0, 1_000_000)),
            },
            Some(prices),
        );
        meter.take(
            &Event::Lean {
                turn: 1,
                id: "c".into(),
                what: "cargo".into(),
                chars_before: 1000,
                chars_after: 100,
            },
            Some(prices),
        );
        meter.take(&started(), None);
        meter.take(&usage(10, 0, 5), None);
        assert_eq!(
            meter.turns.len(),
            2,
            "a subagent's start is no turn of the owner's"
        );
        let first = &meter.turns[0];
        assert_eq!((first.calls, first.tools), (2, 1));
        assert_eq!(first.usage.output_tokens, 1_000_000);
        assert!((first.cost.unwrap() - 3.0).abs() < 1e-9, "{:?}", first.cost);
        assert_eq!(meter.turns[1].cost, None, "no price, no cost");
        assert_eq!(
            meter.tools["bash"],
            ToolCount {
                calls: 1,
                failed: 1
            }
        );
        assert_eq!(meter.lean, (1, 1000, 100));
    }
}
