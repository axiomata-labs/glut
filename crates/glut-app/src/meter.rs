//! The meter, exact (T16): what the session spent and where — per turn of the owner's, per tool, and what Glut lean
//! spared, and how fast the model writes. Counted here for every surface; the TUI's Meter tab and footer and the
//! window's pill draw from the same sums.

use std::collections::HashMap;

use glut::config::Prices;
use glut::model::Usage;
use glut::planning::{TodoItem, TodoStatus};
use glut::{Event, RunConfig};

use crate::session::Engine;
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
        (self.written > 0 && seconds > 0.05).then_some(self.written as f64 / seconds)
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
    /// What this month cost, every session together, in USD: read when the tab opens; `None` where nothing did.
    pub month: Option<f64>,
    /// The prices of each subagent on a model of its own (T37a), by its `task` call: its `Started` says them.
    sub_prices: HashMap<String, Prices>,
    /// When the session's own call under way was sent — the turn's start, or the last tool's answer before it.
    call_sent: Option<std::time::Instant>,
    /// When the call under way sent its first piece, and how many characters it has sent since (TUI10).
    streaming: Option<(std::time::Instant, usize)>,
    /// How many steps the session's model took since its task list was told, and the last one counted; `None` before
    /// the first list.
    list: Option<(u32, u32)>,
}

/// How many steps a task list may stay as it is before both surfaces say so. Glut keeps the list itself after twelve
/// (`glut::run`): older than this, that did not work, or `/nudge off` leaves the list to the model.
const STALE_LIST: u32 = 15;

/// Characters a token of English or code holds, roughly: what the speed is guessed by while an answer streams, before
/// the provider counts its tokens.
const CHARS_PER_TOKEN: f64 = 4.0;

impl Meter {
    /// Tokens a second the answer streaming now comes at, guessed from its characters; `None` when none streams, or
    /// too briefly to say.
    pub fn live_rate(&self) -> Option<f64> {
        let (since, chars) = self.streaming?;
        let seconds = since.elapsed().as_secs_f64();
        (seconds > 0.3 && chars > 0).then_some(chars as f64 / CHARS_PER_TOKEN / seconds)
    }

    /// How many steps ago the task list `items` was last told, where that is long enough to say and something in it is
    /// still open: what it shows may be behind the work.
    pub fn stale_list(&self, items: &[TodoItem]) -> Option<u32> {
        let (steps, _) = self.list?;
        let open = items.iter().any(|item| item.status != TodoStatus::Done);
        (open && steps >= STALE_LIST).then_some(steps)
    }

    /// The speed of the last turn that streamed.
    pub fn last_rate(&self) -> Option<f64> {
        self.turns.iter().rev().find_map(Turn::rate)
    }
}

/// What the meter says beside the sums: the window and how the turn under way stands.
#[derive(Debug, Clone, PartialEq)]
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

impl Window {
    /// How a session on `engine` stands: `used` the prompt's tokens at its last call, `sums` what it used and cost.
    pub fn of(
        config: &RunConfig,
        engine: &Engine,
        meter: &Meter,
        used: u64,
        (usage, cost): (Usage, Option<f64>),
    ) -> Self {
        let compacts_at = engine
            .window
            .filter(|_| config.compaction.auto)
            .map(|(window, _)| glut::compact_from(window, config.max_output_tokens));
        Self {
            used,
            window: engine.window,
            compacts_at,
            effort: engine.endpoint.effort.map(|effort| effort.to_string()),
            budget: budget_left(config, meter),
            usage,
            cost,
            plan: match (engine.signed_in, engine.plan) {
                (true, _) => Some(tr!(
                    meter_plan,
                    page = glut::subscription::chatgpt::USAGE_PAGE
                )),
                (false, Some(known)) => Some(tr!(meter_plan_named, name = known.name)),
                (false, None) => None,
            },
        }
    }

    /// Where the window's size came from, in the language read now; `None` where the window is unknown.
    pub fn source(&self) -> Option<&'static str> {
        self.window.map(|(_, source)| match source {
            crate::session::WINDOW_SET_HERE => tr!(window_set_here),
            crate::session::WINDOW_FROM_LIST => tr!(window_from_list),
            other => other,
        })
    }
}

/// What is left of the owner's budget, which holds per run, and a turn is one: what the turn under way (or the last)
/// spent counts against it. `None` where none is set.
fn budget_left(config: &RunConfig, meter: &Meter) -> Option<String> {
    let budget = &config.budget;
    let turn = meter.turns.last();
    let spent = turn.map_or(0, |turn| turn.usage.budgeted_tokens());
    match (budget.max_tokens, budget.max_usd) {
        (Some(max), _) => Some(tr!(
            budget_tokens_left,
            left = tokens(max.saturating_sub(spent)),
            max = tokens(max)
        )),
        // Glut counts money only with the budget's prices.
        (None, Some(max)) if budget.prices.is_some() => {
            let spent = turn.and_then(|turn| turn.cost).unwrap_or(0.0);
            Some(tr!(
                budget_money_left,
                left = glut::lang::usd((max - spent).max(0.0), 2),
                max = glut::lang::usd(max, 2)
            ))
        }
        (None, Some(max)) => Some(tr!(budget_uncounted, max = glut::lang::usd(max, 2))),
        (None, None) => None,
    }
}

/// The cached part of the input, with its share.
pub fn cached_share(usage: &Usage) -> String {
    if usage.cached_input_tokens == 0 {
        return "0".to_owned();
    }
    format!(
        "{} ({}%)",
        tokens(usage.cached_input_tokens),
        usage.cached_input_tokens * 100 / usage.input_tokens.max(1)
    )
}

impl Meter {
    /// The tools called, the most called first.
    pub fn most_called(&self) -> Vec<(&str, ToolCount)> {
        let mut tools: Vec<(&str, ToolCount)> = self
            .tools
            .iter()
            .map(|(name, count)| (name.as_str(), *count))
            .collect();
        tools.sort_by(|a, b| b.1.calls.cmp(&a.1.calls).then(a.0.cmp(b.0)));
        tools
    }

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
                // A run counts its steps from 1 again.
                if let Some((_, last)) = &mut self.list {
                    *last = 0;
                }
            }
            Event::Todo { turn, .. } if depth == 0 => self.list = Some((0, *turn)),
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
                turn: step,
                input_tokens,
                cached_input_tokens,
                output_tokens,
            } => {
                // A step may count more than one call: a summary beside it, the question how the list stands.
                if let Some((steps, last)) = &mut self.list
                    && depth == 0
                    && *step > *last
                {
                    *steps += 1;
                    *last = *step;
                }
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

    /// Reads what this month cost so far, from the books below `home`.
    pub fn read_month(&mut self, home: &std::path::Path) {
        let usd = crate::spending::spent_now(home).all.usd;
        self.month = (usd > 0.0).then_some(usd);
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
    fn a_list_left_behind_says_for_how_many_steps_while_something_in_it_is_open() {
        let list = |status| {
            vec![TodoItem {
                text: "fix".into(),
                status,
            }]
        };
        let open = list(TodoStatus::InProgress);
        let step = |turn| Event::Usage {
            turn,
            input_tokens: 1,
            cached_input_tokens: 0,
            output_tokens: 1,
        };
        let mut meter = Meter::default();
        meter.take(&started(), None);
        for turn in 1..=30 {
            meter.take(&step(turn), None);
        }
        assert_eq!(meter.stale_list(&open), None, "no list was told yet");
        meter.take(
            &Event::Todo {
                turn: 30,
                items: open.clone(),
            },
            None,
        );
        for turn in 31..=44 {
            meter.take(&step(turn), None);
            // A second call of the same step, and a subagent's, are no step of the session's.
            meter.take(&step(turn), None);
            meter.take(
                &Event::Sub {
                    depth: 1,
                    task: None,
                    event: Box::new(step(turn + 100)),
                },
                None,
            );
        }
        assert_eq!(meter.stale_list(&open), None, "fourteen steps");
        // The next run counts from 1 again, and the list is as old as it was.
        meter.take(&started(), None);
        meter.take(&step(1), None);
        assert_eq!(meter.stale_list(&open), Some(15));
        assert_eq!(meter.stale_list(&list(TodoStatus::Done)), None, "all done");
        meter.take(
            &Event::Todo {
                turn: 1,
                items: open.clone(),
            },
            None,
        );
        assert_eq!(meter.stale_list(&open), None, "told again");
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
